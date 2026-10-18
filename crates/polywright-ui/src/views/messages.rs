//! Drawing one message: Markdown bubbles, question cards, assumption chips
//! and notices. Task cards live in [`super::task_card`].

use eframe::egui::{
    self, Align, FontSelection, Layout, Margin, RichText, Stroke, TextStyle, Ui, text::LayoutJob,
};
use polywright_core::conversation::{Answer, Question};
use polywright_core::decision::{Door, Impact};
use polywright_core::{Command, ConversationId, DecisionId};

use super::common::{self, door_badge};
use super::{Out, UiState};
use crate::markdown::{self, Block, Span};
use crate::model::conversation::Conversation;
use crate::model::ledger::Ledger;
use crate::screens::settings::SettingsSection;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{Button, Size, chip, tag, text_field};

/// How much of the width a user's message may take.
const BUBBLE_SHARE: f32 = 0.86;

/// Who a message is from, which decides its side and look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// The user: a card on the right, in the information tint.
    User,
    /// The Project Agent: plain text on the left, read like a document.
    Agent,
}

/// Draw `add` as a message from `side`: the user's as a tinted card on the
/// right, labelled "You"; the Project Agent's under its name, unboxed.
pub(crate) fn bubble(ui: &mut Ui, side: Side, add: &mut dyn FnMut(&mut Ui)) {
    let p = colors(ui);
    match side {
        Side::User => {
            let max_width = ui.available_width() * BUBBLE_SHARE;
            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                ui.label(Text::Caption.color("You", p.text_tertiary));
                egui::Frame::NONE
                    .fill(p.info_subtle)
                    .stroke(Stroke::new(1.0, p.info_border))
                    .corner_radius(radius::CARD)
                    .inner_margin(Margin::symmetric(space::S12 as i8, space::S8 as i8))
                    .show(ui, |ui| {
                        ui.set_max_width(max_width);
                        ui.with_layout(Layout::top_down(Align::Min), |ui| add(ui));
                    });
            });
        }
        Side::Agent => {
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.label(Text::Caption.color("Project Agent", p.accent_text));
                ui.add_space(space::S2);
                add(ui);
            });
        }
    }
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
    let p = colors(ui);
    let mut job = LayoutJob::default();
    let font = FontSelection::Style(style.unwrap_or(TextStyle::Body));
    let base = ui.style().clone();
    let mut append = |text: RichText| text.append_to(&mut job, &base, font.clone(), Align::Center);
    if !prefix.is_empty() {
        append(RichText::new(prefix).color(p.text_tertiary));
    }
    for span in spans {
        append(match span {
            Span::Text(text) => RichText::new(text).color(p.text),
            Span::Code(code) => RichText::new(code)
                .font(Text::Mono.font())
                .color(p.accent_text)
                .background_color(p.raised_hover),
            Span::Strong(text) => RichText::new(text)
                .font(crate::theme::font(14.0, crate::theme::Weight::SemiBold))
                .color(p.text),
        });
    }
    ui.add(egui::Label::new(job).selectable(true).wrap());
}

/// A fenced code block: mono, on the inset background, selectable.
fn code_block(ui: &mut Ui, code: &str) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::symmetric(space::S12 as i8, space::S8 as i8))
        .show(ui, |ui| {
            ui.add(egui::Label::new(Text::Mono.color(code, p.text)).selectable(true));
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
        let p = colors(ui);
        ui.horizontal_wrapped(|ui| {
            ui.label(Text::Label.color("Question", p.text_tertiary));
            if question.door == Door::OneWay {
                door_badge(ui, Door::OneWay);
            }
            if question.impact == Impact::High {
                tag(ui, "high impact", Tone::Neutral);
            }
            tag(
                ui,
                &common::category_label(question.category).to_lowercase(),
                Tone::Neutral,
            );
        });
        ui.add_space(space::S4);
        markdown(ui, &question.prompt);
        if let Some(refusal) = card.conversation.answer_refusals.get(&question.id) {
            common::refusal(ui, refusal);
        }
        ui.add_space(space::S4);
        match card.conversation.answer_to(&question.id) {
            Some((_, false)) => {
                ui.label(Text::Caption.color("Answered", p.text_tertiary));
            }
            Some((answer, true)) => {
                let text = card.conversation.answer_text(&question.id, answer);
                let line = format!("Sending your answer: {text}");
                ui.label(Text::Callout.color(line, p.text_secondary));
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
            let mut response = chip(ui, &option.label, false, &option.label);
            if !option.description.is_empty() {
                response = response.on_hover_text(&option.description);
            }
            if response.clicked() {
                chosen = Some(Answer::Option(index));
            }
            if question.recommended == Some(index) {
                tag(ui, "recommended", Tone::Accent);
            }
        }
    });
    if question.allow_free_text {
        ui.add_space(space::S4);
        let draft = ui_state
            .answer_drafts
            .entry(question.id.clone())
            .or_default();
        let hint = "Or answer in your own words";
        text_field(ui, draft, "Your answer", hint);
        let text = draft.trim().to_string();
        ui.add_space(space::S4);
        let sent = Button::primary("Send answer")
            .size(Size::Small)
            .enabled(!text.is_empty())
            .show(ui)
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
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::symmetric(space::S12 as i8, space::S4 as i8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(Text::Callout.color(format!("Assumed: {text}"), p.text_secondary));
                if chip.ledger.is_superseded(decision) {
                    ui.label(Text::Caption.color("(changed)", p.text_tertiary));
                } else if chip.conversation.changing.contains(decision) {
                    ui.label(Text::Caption.color("Change sent", p.text_tertiary));
                } else if !editing(ui_state, decision)
                    && crate::widgets::link(ui, "Change").clicked()
                {
                    ui_state.assumption_edit = Some((decision.clone(), String::new()));
                }
            });
            if let Some(refusal) = chip.conversation.change_refusals.get(decision) {
                common::refusal(ui, refusal);
            }
            let outcome = match ui_state.assumption_edit.as_mut() {
                Some((editing, text)) if editing == decision => correction(ui, text),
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
fn correction(ui: &mut Ui, text: &mut String) -> Option<Option<String>> {
    text_field(ui, text, "Correction", "What should it be instead?");
    let correction = text.trim().to_string();
    let mut outcome = None;
    ui.horizontal(|ui| {
        let ready = !correction.is_empty();
        let clicked = Button::primary("Send change")
            .size(Size::Small)
            .enabled(ready)
            .show(ui)
            .clicked();
        if clicked {
            outcome = Some(Some(correction.clone()));
        }
        if Button::ghost("Cancel").size(Size::Small).show(ui).clicked() {
            outcome = Some(None);
        }
    });
    outcome
}

/// A notice from PolyWright in the conversation, such as a turn that hit
/// its step limit or a missing key: a calm inline row. One that mentions
/// Settings offers to open them.
pub(crate) fn notice(ui: &mut Ui, text: &str, ui_state: &mut UiState) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.warning_subtle)
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::symmetric(space::S12 as i8, space::S8 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(Text::Callout.color(text, p.text)).wrap());
            if text.contains("Settings") && crate::widgets::link(ui, "Open Settings").clicked() {
                ui_state.open_settings = Some(SettingsSection::Model);
            }
        });
}

/// Something PolyWright says in passing, quietly.
pub(crate) fn system(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(Text::Caption.color(text, colors(ui).text_tertiary)).wrap());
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
        Some(line) => crate::format::truncate_end(line, THINKING_CHARS),
        None => "Thinking…".to_string(),
    }
}

/// The most characters of reasoning the thinking line shows.
pub(crate) const THINKING_CHARS: usize = 120;

#[cfg(test)]
mod tests;
