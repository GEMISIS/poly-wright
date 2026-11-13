//! The conversation's building blocks: the user's messages, the agent's
//! Markdown, the thinking line, question cards, assumptions and notices.
//!
//! The drawer's Chat and the Project Creator's interview both draw with
//! these, so each one takes only what it shows:
//!
//! ```ignore
//! user_message(ui, "Add a footer", UserMeta { panel: Some("Roadmap"), ..UserMeta::default() });
//! agent_message(ui, "Project Agent", &mut |ui| markdown(ui, reply));
//! thinking(ui, "Reading the store…");
//! question(ui, &question, QuestionCard { conversation, id, ui_state }, &mut out);
//! assumption(ui, &decision, "Quarters are named Q1–Q4.", chip, ui_state, &mut out);
//! notice(ui, "Stopped after 24 steps.", ui_state);
//! ```
//!
//! Task cards live in [`super::task_card`], and the composer in
//! [`super::conversation`].

use eframe::egui::{
    self, Align, Color32, CornerRadius, Layout, Margin, OpenUrl, Rect, RichText, Role, Sense,
    Stroke, Ui, Vec2, WidgetInfo, WidgetText, text::LayoutJob, vec2,
};
use polywright_core::conversation::{
    Answer, ConversationKind, FileContext, NoticeTone, Question, shown_summary,
};
use polywright_core::decision::{Door, Impact};
use polywright_core::{Command, ConversationId, DecisionId};

use super::common::{self, door_badge};
use super::editor::file_link;
use super::{Out, UiState};
use crate::icons::{self, Icon};
use crate::markdown::{self, Block, Span};
use crate::model::conversation::Conversation;
use crate::model::ledger::Ledger;
use crate::screens::settings::SettingsSection;
use crate::theme::{Text, Tone, Weight, colors, font, radius, space};
use crate::widgets::{
    Button, Size, TextArea, chip, disclosure, divider, link, spinner, tag, text_field, text_link,
};

/// How much of the width a user's message may take.
const BUBBLE_SHARE: f32 = 0.86;

/// What the user's messages are labelled.
pub(crate) const YOU: &str = "You";

/// The label over the agent's messages in a conversation of `kind`.
pub(crate) fn agent_name(kind: ConversationKind) -> &'static str {
    if kind.is_creator() {
        "Project Creator"
    } else {
        "Project Agent"
    }
}

/// What a user's message shows besides its text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct UserMeta<'a> {
    /// The title of the panel it was asked from, if it was.
    pub(crate) panel: Option<&'a str>,
    /// The part of a file it is about, if it is about one.
    pub(crate) file: Option<&'a FileContext>,
    /// Where it is when it has not arrived yet, such as `Queued`.
    pub(crate) state: Option<&'a str>,
}

/// A message from the user: a card in the information tint on the right,
/// labelled "You", with the panel it was asked from and, while it is on its
/// way, where it is.
pub(crate) fn user_message(ui: &mut Ui, text: &str, meta: UserMeta<'_>) {
    let p = colors(ui);
    let max_width = ui.available_width() * BUBBLE_SHARE;
    ui.with_layout(Layout::top_down(Align::Max), |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(caption_strong(YOU, p.text_tertiary));
                if let Some(panel) = meta.panel {
                    ui.add_space(space::S4);
                    tag(ui, &format!("from {panel}"), Tone::Info);
                }
                if let Some(file) = meta.file {
                    ui.add_space(space::S4);
                    file_chip(ui, file);
                }
            });
        });
        ui.add_space(space::S4);
        egui::Frame::NONE
            .fill(p.info_subtle)
            .stroke(Stroke::new(1.0, p.info_border))
            .corner_radius(radius::CARD)
            .inner_margin(Margin::symmetric(space::S12 as i8, 10))
            .show(ui, |ui| {
                ui.set_max_width(max_width);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    markdown(ui, text);
                    if let Some(state) = meta.state {
                        ui.add_space(space::S4);
                        ui.label(Text::Caption.color(state, p.text_tertiary));
                    }
                });
            });
    });
}

/// The part of a file a message is about, such as `App.tsx · lines 12–18`,
/// which opens the file.
fn file_chip(ui: &mut Ui, file: &FileContext) {
    let label = file.label();
    let open = Button::ghost(&label)
        .icon(Icon::File)
        .size(Size::Small)
        .name(format!("Open {label}"))
        .show(ui)
        .on_hover_text(file.path.as_str());
    if open.clicked() {
        super::editor::open_later(ui.ctx(), &file.path);
    }
}

/// A message from the agent, `who`: its name over `add`'s contents, unboxed,
/// read like a document.
pub(crate) fn agent_message(ui: &mut Ui, who: &str, add: &mut dyn FnMut(&mut Ui)) {
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        agent_label(ui, who);
        ui.add_space(space::S8);
        add(ui);
    });
}

/// The agent's name, after a small sparkle.
pub(crate) fn agent_label(ui: &mut Ui, who: &str) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4 + 2.0;
        icons::show(ui, Icon::Sparkle, 12.0, p.accent);
        ui.label(caption_strong(who, p.text_secondary));
    });
}

/// Caption text at medium weight, as message labels use.
fn caption_strong(text: &str, color: Color32) -> RichText {
    Text::Caption
        .rich(text)
        .font(font(Text::Caption.size(), Weight::Medium))
        .color(color)
}

/// Draw `text` as Markdown: paragraphs, headings, lists, quotes, tables,
/// code and links. A diagram's source shows as code.
pub(crate) fn markdown(ui: &mut Ui, text: &str) {
    markdown_headed(ui, text, heading_style);
}

/// Draw `text` as [`markdown`] does, its headings set as `heading` says:
/// quieter ones where the text sits inside something else.
pub(crate) fn markdown_headed(ui: &mut Ui, text: &str, heading: fn(u8) -> Text) {
    let mut diagram = |ui: &mut Ui, _: usize, source: &str| code_block(ui, source);
    markdown_with(
        ui,
        text,
        Prose {
            heading,
            diagram: &mut diagram,
        },
    );
}

/// A task's summary: the line a person reads, then an agent's JSON answer
/// behind a Details disclosure. A summary saved before answers were split
/// (`details` is `None`) that is JSON is split here, so raw JSON never
/// leads.
pub(crate) fn summary(ui: &mut Ui, summary: &str, details: Option<&str>) {
    let (line, details) = match details {
        Some(details) => (summary.to_string(), Some(details.to_string())),
        None => shown_summary(summary),
    };
    markdown(ui, &line);
    if let Some(details) = details {
        ui.add_space(space::S4);
        json_details(ui, &details);
    }
}

/// `json` behind a Details disclosure, as code.
pub(crate) fn json_details(ui: &mut Ui, json: &str) {
    disclosure(ui, "Details", |ui| code_block(ui, json));
}

/// How a piece of Markdown is set where it is shown.
pub(crate) struct Prose<'a> {
    /// The style of a heading at each level.
    pub(crate) heading: fn(u8) -> Text,
    /// Draws a ```` ```mermaid ```` block, given its position among the
    /// text's diagrams (from 0) and its source.
    pub(crate) diagram: &'a mut dyn FnMut(&mut Ui, usize, &str),
}

/// Draw `text` as Markdown, set as `prose` says.
pub(crate) fn markdown_with(ui: &mut Ui, text: &str, prose: Prose<'_>) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let p = colors(ui);
        let mut previous: Option<Block> = None;
        let (mut diagrams, mut tables) = (0, 0);
        for block in markdown::parse(text) {
            if let Some(before) = &previous {
                ui.add_space(gap(before, &block));
            }
            match &block {
                Block::Paragraph(spans) => runs(ui, spans, Text::Body, p.text),
                Block::Heading(level, spans) => runs(ui, spans, (prose.heading)(*level), p.text),
                Block::Bullet(spans) => item(ui, None, spans),
                Block::Numbered(number, spans) => item(ui, Some(number), spans),
                Block::Code(code) => code_block(ui, code),
                Block::Diagram(source) => {
                    (prose.diagram)(ui, diagrams, source);
                    diagrams += 1;
                }
                Block::Quote(spans) => quote(ui, spans),
                Block::Table { header, rows } => {
                    let id = ui.scope_id().with(("markdown-table", tables));
                    super::table::show(ui, id, header, rows);
                    tables += 1;
                }
                Block::Rule => divider(ui),
            }
            previous = Some(block);
        }
    });
}

/// A quote: its text in the secondary color, beside a soft bar.
fn quote(ui: &mut Ui, spans: &[Span]) {
    let p = colors(ui);
    let shown = egui::Frame::NONE
        .inner_margin(Margin {
            left: space::S16 as i8,
            ..Margin::ZERO
        })
        .show(ui, |ui| runs(ui, spans, Text::Body, p.text_secondary));
    let rect = shown.response.rect;
    let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
    ui.painter()
        .rect_filled(bar, CornerRadius::same(2), p.border_strong);
}

/// The space between two blocks: list items sit close, a heading opens a
/// section.
fn gap(before: &Block, block: &Block) -> f32 {
    let listed = |block: &Block| matches!(block, Block::Bullet(_) | Block::Numbered(..));
    if listed(before) && listed(block) {
        space::S4
    } else if matches!(block, Block::Heading(..)) {
        space::S16
    } else if matches!(before, Block::Heading(..)) {
        space::S8
    } else {
        space::S8 + 2.0
    }
}

/// How a heading at `level` is set: the top two as headlines, the rest as
/// strong body text.
pub(crate) fn heading_style(level: u8) -> Text {
    if level <= 2 {
        Text::Headline
    } else {
        Text::BodyStrong
    }
}

/// How a heading at `level` is set in a document a panel shows: the first
/// as a title, the second as a headline, the rest as strong body text.
pub(crate) fn document_heading(level: u8) -> Text {
    match level {
        1 => Text::Title,
        2 => Text::Headline,
        _ => Text::BodyStrong,
    }
}

/// A list item: its bullet or number in a hanging column, its text beside.
fn item(ui: &mut Ui, number: Option<&str>, spans: &[Span]) {
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let line = Text::Body.line_height();
        let (rect, _) = ui.allocate_exact_size(vec2(22.0, line), Sense::hover());
        match number {
            Some(number) => {
                ui.painter().text(
                    rect.left_center() + vec2(2.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    number,
                    Text::Body.font(),
                    p.text_tertiary,
                );
            }
            None => {
                let center = rect.left_center() + vec2(7.0, 0.0);
                ui.painter().circle_filled(center, 2.5, p.text_tertiary);
            }
        }
        runs(ui, spans, Text::Body, p.text);
    });
}

/// One wrapped block of runs in `style` and `color`. A block with links
/// lays its runs out in a wrapping row, so each link can be clicked.
fn runs(ui: &mut Ui, spans: &[Span], style: Text, color: Color32) {
    let has_link = spans.iter().any(
        |span| matches!(span, Span::Link { url, .. } if safe_url(url) || file_link(url).is_some()),
    );
    if !has_link {
        ui.add(
            egui::Label::new(job(ui, spans, style, color))
                .selectable(true)
                .wrap(),
        );
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let mut pending: Vec<Span> = Vec::new();
        for span in spans {
            match span {
                Span::Link { text, url } if safe_url(url) => {
                    if !pending.is_empty() {
                        let run = job(ui, &std::mem::take(&mut pending), style, color);
                        ui.add(egui::Label::new(run).selectable(true).wrap());
                    }
                    let response = text_link(ui, text, style).on_hover_text(url.as_str());
                    if response.clicked() {
                        ui.ctx().open_url(OpenUrl::new_tab(url));
                    }
                }
                Span::Link { text, url } if file_link(url).is_some() => {
                    let path = file_link(url).unwrap_or_default();
                    if !pending.is_empty() {
                        let run = job(ui, &std::mem::take(&mut pending), style, color);
                        ui.add(egui::Label::new(run).selectable(true).wrap());
                    }
                    let response = text_link(ui, text, style).on_hover_text(path);
                    if response.clicked() {
                        super::editor::open_later(ui.ctx(), path);
                    }
                }
                other => pending.push(other.clone()),
            }
        }
        if !pending.is_empty() {
            ui.add(
                egui::Label::new(job(ui, &pending, style, color))
                    .selectable(true)
                    .wrap(),
            );
        }
    });
}

/// Whether a link may be opened: only web and mail links leave the app.
pub(crate) fn safe_url(url: &str) -> bool {
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
}

/// The runs as one layout job in `style` and `color`: code in mono on a
/// soft tint, bold in SemiBold, italics slanted, a link that cannot be
/// opened as plain text.
fn job(ui: &Ui, spans: &[Span], style: Text, color: Color32) -> LayoutJob {
    let p = colors(ui);
    let mut job = LayoutJob::default();
    let base = ui.style().clone();
    let font = egui::FontSelection::FontId(style.font());
    for span in spans {
        let text = match span {
            Span::Text(text) | Span::Link { text, .. } => style.color(text, color),
            Span::Code(code) => style
                .rich(code)
                .font(font_mono(style))
                .color(color)
                .background_color(p.hairline),
            Span::Strong(text) => style
                .rich(text)
                .font(crate::theme::font(style.size(), Weight::SemiBold))
                .color(color),
            Span::Emphasis(text) => style.color(text, color).italics(),
        };
        text.append_to(&mut job, &base, font.clone(), Align::Center);
    }
    job
}

/// Mono type a point smaller than `style`, so code sits evenly in a line.
fn font_mono(style: Text) -> egui::FontId {
    crate::theme::font(style.size() - 1.0, Weight::Mono)
}

/// A fenced code block: mono, on the inset background, selectable. Lines stay
/// as written: a line wider than the block scrolls sideways inside it, and
/// never spills out of it.
pub(crate) fn code_block(ui: &mut Ui, code: &str) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::symmetric(space::S12 as i8, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let text = Text::Mono.color(code, p.text).line_height(Some(18.0));
            egui::ScrollArea::horizontal()
                .id_salt(code)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(egui::Label::new(text).selectable(true).extend());
                });
        });
}

/// The line that says the agent is thinking: a pulsing dot, then `line`
/// with a soft light passing over it.
pub(crate) fn thinking(ui: &mut Ui, line: &str) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        crate::widgets::status_dot(ui, Tone::Accent, true);
        let galley = WidgetText::from(Text::Callout.rich(line)).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            ui.available_width(),
            Text::Callout.font(),
        );
        let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, line));
        ui.painter()
            .galley(rect.min, galley.clone(), p.text_tertiary);
        let time = ui.input(|input| input.time) as f32;
        for (width, alpha) in [(72.0, 0.35), (40.0, 0.6), (16.0, 1.0)] {
            let band = shimmer_band(rect, time, width);
            ui.painter().with_clip_rect(band).galley(
                rect.min,
                galley.clone(),
                p.text.gamma_multiply(alpha),
            );
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f32(
                crate::widgets::indicator::FRAME_SECS,
            ));
    });
}

/// How long the thinking shimmer takes to cross its line, in seconds.
pub(crate) const SHIMMER_SECS: f32 = 1.8;

/// The part of `rect` the shimmer lights at `time`: a band `width` wide
/// moving left to right, centered on the same point for every width.
pub(crate) fn shimmer_band(rect: Rect, time: f32, width: f32) -> Rect {
    let phase = (time / SHIMMER_SECS).fract();
    let travel = rect.width() + 80.0;
    let center = rect.left() - 40.0 + phase * travel;
    Rect::from_x_y_ranges(center - width / 2.0..=center + width / 2.0, rect.y_range())
}

/// Why something was refused, where it was asked: the x and the words in
/// the color of failure.
pub(crate) fn refusal(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(12.0, 18.0), Sense::hover());
        let icon = Rect::from_center_size(rect.center(), Vec2::splat(12.0));
        icons::paint(ui.painter(), icon, Icon::Close, p.danger);
        ui.add(egui::Label::new(Text::Callout.color(text, p.danger)).wrap());
    });
}

/// What a question card reads and changes.
pub(crate) struct QuestionCard<'a> {
    /// The conversation it is in.
    pub(crate) conversation: &'a Conversation,
    /// Its id there.
    pub(crate) id: &'a ConversationId,
    /// The options chosen and the free-text answers being written.
    pub(crate) ui_state: &'a mut UiState,
}

/// What a question's Answer button says.
pub(crate) const ANSWER: &str = "Answer";

/// What the Submit button of a long answer says.
pub(crate) const SUBMIT: &str = "Submit";

/// A question: the prompt as its title, how much it matters, and options to
/// choose and then confirm with Answer. Once answered it folds down to the
/// answer.
pub(crate) fn question(
    ui: &mut Ui,
    question: &Question,
    card: QuestionCard<'_>,
    out: &mut Out<'_>,
) {
    let answered = card
        .conversation
        .answer_to(&question.id)
        .map(|(answer, sending)| {
            let text = card.conversation.answer_text(&question.id, answer);
            (text, sending)
        });
    let (title, body) = prompt_parts(&question.prompt);
    if let Some((text, false)) = &answered {
        folded(ui, title, text);
        return;
    }
    common::card(ui, &mut |ui| {
        let p = colors(ui);
        ui.add(egui::Label::new(Text::Headline.color(title, p.text)).wrap());
        if let Some(body) = body {
            ui.add_space(space::S8);
            markdown(ui, body);
        }
        ui.add_space(space::S8);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S4 + 2.0;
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
        ui.add_space(space::S12);
        if let Some(refused) = card.conversation.answer_refusals.get(&question.id) {
            refusal(ui, refused);
            ui.add_space(space::S8);
        }
        match &answered {
            Some((text, _)) => {
                ui.horizontal(|ui| {
                    spinner(ui, 14.0);
                    let line = format!("Sending your answer: {text}");
                    ui.label(Text::Callout.color(line, p.text_secondary));
                });
            }
            None => options(ui, question, card.id, card.ui_state, out),
        }
    });
}

/// A question's prompt as its card shows it: the first paragraph as its
/// title, and the rest, when there is more (the evidence behind it, what
/// saying yes does), as Markdown under it.
pub(crate) fn prompt_parts(prompt: &str) -> (&str, Option<&str>) {
    match prompt.split_once("\n\n") {
        Some((title, rest)) if !rest.trim().is_empty() => (title.trim(), Some(rest.trim())),
        Some((title, _)) => (title.trim(), None),
        None => (prompt.trim(), None),
    }
}

/// An answered question, folded: a check, the prompt, and the answer.
fn folded(ui: &mut Ui, prompt: &str, answer: &str) {
    let p = colors(ui);
    egui::Frame::NONE
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::symmetric(space::S12 as i8, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 18.0), Sense::hover());
                let icon = Rect::from_center_size(rect.center(), Vec2::splat(14.0));
                icons::paint(ui.painter(), icon, Icon::Check, p.success);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = space::S2;
                    ui.add(egui::Label::new(Text::Callout.color(prompt, p.text_secondary)).wrap());
                    ui.add(egui::Label::new(Text::BodyStrong.color(answer, p.text)).wrap());
                });
            });
        });
}

/// An open question's choices: option chips, the recommended one marked,
/// the chosen option's meaning, an optional answer in the user's own words,
/// and Answer, which sends whichever is given.
fn options(
    ui: &mut Ui,
    question: &Question,
    conversation: &ConversationId,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let p = colors(ui);
    let mut chosen = ui_state.chat.choices.get(&question.id).copied();
    if !question.options.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(space::S8, space::S8);
            for (index, option) in question.options.iter().enumerate() {
                let selected = chosen == Some(index);
                let mut response = chip(ui, &option.label, selected, &option.label);
                if !option.description.is_empty() {
                    response = response.on_hover_text(&option.description);
                }
                if response.clicked() {
                    chosen = (!selected).then_some(index);
                }
                if question.recommended == Some(index) {
                    ui.add_space(-space::S4);
                    tag(ui, "recommended", Tone::Secondary);
                    ui.add_space(space::S4);
                }
            }
        });
        let meaning = chosen
            .and_then(|index| question.options.get(index))
            .map(|option| option.description.as_str())
            .filter(|text| !text.is_empty());
        if let Some(meaning) = meaning {
            ui.add_space(space::S8);
            ui.add(egui::Label::new(Text::Callout.color(meaning, p.text_secondary)).wrap());
        }
    }
    let mut written = String::new();
    let mut entered = false;
    if question.allow_free_text {
        ui.add_space(space::S12);
        let draft = ui_state
            .answer_drafts
            .entry(question.id.clone())
            .or_default();
        let hint = "Or answer in your own words";
        let area = TextArea::new(draft, "Your answer").placeholder(hint);
        // A short answer sends on Enter; a long one is prose, so Enter adds a
        // line and Submit sends.
        let area = match question.long_answer {
            true => area.rows(4, 12),
            false => area.rows(1, 6).submit_on_enter(),
        };
        let field = area.show(ui);
        entered = field.submitted;
        written = draft.trim().to_string();
        if field.response.changed() && !written.is_empty() {
            chosen = None;
        }
    }
    match chosen {
        Some(index) => ui_state.chat.choices.insert(question.id.clone(), index),
        None => ui_state.chat.choices.remove(&question.id),
    };
    let answer = if written.is_empty() {
        chosen.map(Answer::Option)
    } else {
        Some(Answer::Text(written))
    };
    ui.add_space(space::S12);
    let mut sent = false;
    trailing(ui, &mut |ui| {
        let label = if question.long_answer { SUBMIT } else { ANSWER };
        sent = Button::primary(label)
            .size(Size::Small)
            .min_width(88.0)
            .enabled(answer.is_some())
            .show(ui)
            .clicked();
    });
    if let Some(answer) = answer.filter(|_| sent || entered) {
        ui_state.answer_drafts.remove(&question.id);
        ui_state.chat.choices.remove(&question.id);
        out.outbox.push(Command::AnswerQuestion {
            conversation: conversation.clone(),
            question: question.id.clone(),
            answer,
        });
    }
}

/// What an assumption reads.
pub(crate) struct AssumptionChip<'a> {
    /// The conversation it is in.
    pub(crate) conversation: &'a Conversation,
    /// Its id there.
    pub(crate) id: &'a ConversationId,
    /// The ledger, which says whether it was changed.
    pub(crate) ledger: &'a Ledger,
}

/// An assumption the agent made, as a quiet inline card, with a way to
/// change it.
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
        .inner_margin(Margin::symmetric(space::S12 as i8, space::S8 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                icons::show(ui, Icon::Info, 14.0, p.text_tertiary);
                ui.label(Text::Callout.color(format!("Assumed: {text}"), p.text_secondary));
                if chip.ledger.is_superseded(decision) {
                    tag(ui, "changed", Tone::Neutral);
                } else if chip.conversation.changing.contains(decision) {
                    spinner(ui, 12.0);
                    ui.label(Text::Caption.color(CHANGE_SENT, p.text_tertiary));
                } else if !editing(ui_state, decision) && link(ui, "Change").clicked() {
                    ui_state.assumption_edit = Some((decision.clone(), String::new()));
                }
            });
            if let Some(refused) = chip.conversation.change_refusals.get(decision) {
                ui.add_space(space::S4);
                refusal(ui, refused);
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

/// What an assumption says while its change is on its way.
pub(crate) const CHANGE_SENT: &str = "Sending your change…";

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
    ui.add_space(space::S8);
    text_field(ui, text, "Correction", "What should it be instead?");
    let correction = text.trim().to_string();
    let mut outcome = None;
    ui.add_space(space::S8);
    trailing(ui, &mut |ui| {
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
/// its step limit, a missing key or a project that is set up: a calm inline
/// row with an icon for its tone. One that mentions Settings offers to open
/// them.
pub(crate) fn notice(ui: &mut Ui, text: &str, tone: NoticeTone, ui_state: &mut UiState) {
    let p = colors(ui);
    // A check for news that something worked, such as a project that is set
    // up; the warning triangle for everything else.
    let (glyph, color) = match tone {
        NoticeTone::Success => (Icon::Check, p.success),
        NoticeTone::Warning => (Icon::Warning, p.warning),
    };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 18.0), Sense::hover());
        let icon = Rect::from_center_size(rect.center(), Vec2::splat(14.0));
        icons::paint(ui.painter(), icon, glyph, color);
        ui.vertical(|ui| {
            ui.add(egui::Label::new(Text::Callout.color(text, p.text_secondary)).wrap());
            if text.contains("Settings") && link(ui, "Open Settings").clicked() {
                ui_state.open_settings = Some(SettingsSection::Model);
            }
        });
    });
}

/// Something PolyWright says in passing, quietly and centered.
pub(crate) fn system(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    ui.vertical_centered(|ui| {
        let label = Text::Caption.color(text, p.text_tertiary);
        ui.add(egui::Label::new(label).wrap().halign(Align::Center));
    });
}

/// The line that shows what the agent is thinking: the latest line of its
/// reasoning summary, cut short, or `Thinking…` before there is one.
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

/// A row of buttons set against the right edge, one line tall; the first
/// one `add` draws is the rightmost.
pub(crate) fn trailing(ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| add(ui));
    });
}

/// A soft tile holding `icon`, as task cards and the empty chat use.
pub(crate) fn icon_tile(ui: &mut Ui, icon: Icon, side: f32, tone: Tone) {
    let p = colors(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let corner = CornerRadius::same((side * 0.28).round() as u8);
    ui.painter().rect_filled(rect, corner, p.tone_subtle(tone));
    let inner = Rect::from_center_size(rect.center(), Vec2::splat(side * 0.55));
    icons::paint(ui.painter(), inner, icon, p.tone(tone));
}

#[cfg(test)]
mod tests;
