//! The Project Creator's proposal: the one-way door question that ends the
//! interview, read back out of the question and shown as a summary card
//! with `Create <Name>` and `Change something`.
//!
//! The Project Creator asks it as an ordinary question whose prompt reads
//!
//! ```text
//! Create "Northstar"?
//!
//! A local-first planning app for small product teams.
//!
//! Kind: desktop app
//! Tools: Tauri, TypeScript
//! Why: Offline first, and one binary per platform.
//!
//! This saves the project's configuration with the code, …
//! ```
//!
//! with the options "Create it" (or "Set it up") and "Change something".
//! A project of any kind reads the same way: `Kind: a weekly YouTube
//! channel` and `Tools: DaVinci Resolve, YouTube Studio`. Proposals made
//! before tools had their name said `Stack:`, which still reads.

use eframe::egui::{self, Align, Layout, Ui};
use polywright_core::conversation::{Answer, MessageContent, Question};
use polywright_core::decision::Door;
use polywright_core::{Command, ConversationId};

use super::frame;
use crate::icons::{self, Icon};
use crate::model::conversation::Conversation;
use crate::theme::{Text, Tone, colors, space};
use crate::views::conversation::composer::{Composer, ComposerAction, composer_card};
use crate::widgets::indicator::initials;
use crate::widgets::{Button, CardOpts, Size, card, divider, monogram, tag};

/// What the proposal does when accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// Create a new project.
    Create,
    /// Set an existing folder up.
    SetUp,
}

/// The proposal, read out of its question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proposal {
    /// What accepting it does.
    pub(crate) action: Action,
    /// The project's name.
    pub(crate) name: String,
    /// What it is, in a sentence or two.
    pub(crate) description: String,
    /// What the project is, in the user's own words.
    pub(crate) kind: String,
    /// The tools its workflow uses: apps, services and languages.
    pub(crate) tools: Vec<String>,
    /// Why the Project Creator proposes it this way.
    pub(crate) why: String,
    /// What accepting it changes, in plain words.
    pub(crate) note: String,
}

/// The label of the option that sends the user back to the interview.
const CHANGE: &str = "Change something";

/// `question` as a proposal, if it is one.
pub(crate) fn parse(question: &Question) -> Option<Proposal> {
    let is_proposal = question.door == Door::OneWay
        && question.options.len() == 2
        && question.options[1].label == CHANGE;
    if !is_proposal {
        return None;
    }
    let mut paragraphs = question.prompt.split("\n\n").map(str::trim);
    let header = paragraphs.next().unwrap_or_default();
    let (action, rest) = if let Some(rest) = header.strip_prefix("Create \"") {
        (Action::Create, rest)
    } else {
        (Action::SetUp, header.strip_prefix("Set up \"")?)
    };
    let name = rest.strip_suffix("\"?")?.to_string();
    let mut description = Vec::new();
    let mut facts = None;
    let mut note = Vec::new();
    for paragraph in paragraphs {
        match facts {
            None if paragraph.starts_with("Kind:") => facts = Some(paragraph),
            None => description.push(paragraph),
            Some(_) => note.push(paragraph),
        }
    }
    let facts = facts?;
    let fact = |keys: &[&str]| {
        facts
            .lines()
            .find_map(|line| keys.iter().find_map(|key| line.strip_prefix(key)))
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let tools = fact(&["Tools:", "Stack:"])
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect();
    Some(Proposal {
        action,
        name,
        description: description.join("\n\n"),
        kind: fact(&["Kind:"]),
        tools,
        why: fact(&["Why:"]),
        note: note.join("\n\n"),
    })
}

/// The latest question in `conversation`, if it is a proposal that is
/// still open: not answered, and not on its way back to the interview.
/// Accepting it keeps it on show until setting up starts.
pub(crate) fn open(conversation: &Conversation) -> Option<(&ConversationId, &Question, Proposal)> {
    let id = conversation.id.as_ref()?;
    let question =
        conversation
            .messages
            .iter()
            .rev()
            .find_map(|message| match &message.content {
                MessageContent::Question(question) => Some(question),
                _ => None,
            })?;
    let proposal = parse(question)?;
    match conversation.answer_to(&question.id) {
        None | Some((Answer::Option(0), true)) => Some((id, question, proposal)),
        Some(_) => None,
    }
}

/// What the proposal card reads and changes.
pub(crate) struct Review<'a> {
    /// The conversation it is in.
    pub(crate) conversation: &'a Conversation,
    /// Its id there.
    pub(crate) id: &'a ConversationId,
    /// The change being written, while the user writes one.
    pub(crate) change: &'a mut Option<String>,
    /// Commands for the project's service.
    pub(crate) outbox: &'a mut Vec<Command>,
    /// Whether to offer "Skip the interview", when setting a folder up.
    pub(crate) skip: bool,
    /// Whether the basic configuration is being saved.
    pub(crate) skipping: bool,
}

/// Where the card remembers to bring the change field into view.
fn scroll_id() -> egui::Id {
    egui::Id::unique("polywright-proposal-change")
}

/// What the user chose on the card, beyond answering it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    /// Skip the interview: save a basic configuration.
    Skip,
}

/// Draw the proposal as a summary card, answering `question` from it.
pub(crate) fn show(
    ui: &mut Ui,
    question: &Question,
    proposal: &Proposal,
    review: Review<'_>,
) -> Option<Choice> {
    let mut choice = None;
    let name = format!("Proposal: {}", proposal.name);
    let opts = CardOpts {
        padding: space::S24,
        name: &name,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        summary(ui, proposal);
        let p = colors(ui);
        ui.add_space(space::S20);
        divider(ui);
        ui.add_space(space::S16);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            icons::show(ui, Icon::Info, 16.0, p.text_tertiary);
            ui.add(egui::Label::new(Text::Callout.color(&proposal.note, p.text_secondary)).wrap());
        });
        if let Some(refusal) = review.conversation.answer_refusals.get(&question.id) {
            ui.add_space(space::S12);
            frame::problem(ui, refusal);
        }
        ui.add_space(space::S20);
        choice = actions(ui, question, proposal, review);
    });
    choice
}

/// The proposal's facts: the monogram and name, the kind, the description,
/// the tools and why.
fn summary(ui: &mut Ui, proposal: &Proposal) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        monogram(ui, &initials(&proposal.name), &proposal.name, 44.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::S2;
            ui.label(Text::Title.color(&proposal.name, p.text));
            if !proposal.kind.is_empty() {
                ui.label(Text::Mono.color(&proposal.kind, p.text_tertiary));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            tag(ui, "one-way door", Tone::Warning);
        });
    });
    if !proposal.description.is_empty() {
        ui.add_space(space::S16);
        ui.add(egui::Label::new(Text::Body.color(&proposal.description, p.text)).wrap());
    }
    if !proposal.tools.is_empty() {
        ui.add_space(space::S16);
        ui.label(Text::Label.color("Tools", p.text_tertiary));
        ui.add_space(space::S8);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(space::S8, space::S8);
            for part in &proposal.tools {
                tag(ui, part, Tone::Secondary);
            }
        });
    }
    if !proposal.why.is_empty() {
        ui.add_space(space::S16);
        ui.label(Text::Label.color("Why", p.text_tertiary));
        ui.add_space(space::S4);
        ui.add(egui::Label::new(Text::Callout.color(&proposal.why, p.text_secondary)).wrap());
    }
}

/// The card's buttons, or the field for what to change.
fn actions(
    ui: &mut Ui,
    question: &Question,
    proposal: &Proposal,
    review: Review<'_>,
) -> Option<Choice> {
    let Review {
        conversation,
        id,
        change,
        outbox,
        skip,
        skipping,
    } = review;
    let accepting = conversation.answer_to(&question.id).is_some();
    let mut answer = None;
    let mut choice = None;
    let mut cancel = false;
    if let Some(text) = change.as_mut() {
        ui.horizontal(|ui| {
            ui.label(Text::BodyStrong.color("What should change?", colors(ui).text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Button::ghost("Cancel").size(Size::Small).show(ui).clicked() {
                    cancel = true;
                }
            });
        });
        ui.add_space(space::S8);
        let composer = Composer {
            placeholder: "Use SQLite instead, and call it Northstar Planner…",
            focus: text.is_empty(),
            text,
            running: false,
            stopping: false,
            held: crate::views::attachments::Held::Nothing,
        };
        if let Some(ComposerAction::Send(text)) = composer_card(ui, composer) {
            answer = Some(Answer::Text(text));
        }
        // Bring the field into view the frame after it opens.
        if ui.data_mut(|data| data.remove_temp::<bool>(scroll_id())) == Some(true) {
            ui.scroll_to_cursor(Some(Align::Center));
        }
        if cancel || answer.is_some() {
            *change = None;
        }
    } else {
        ui.horizontal(|ui| {
            let verb = match proposal.action {
                Action::Create => "Create",
                Action::SetUp => "Set up",
            };
            let accept = Button::primary(format!("{verb} {}", proposal.name))
                .size(Size::Large)
                .loading(accepting)
                .show(ui);
            if accept.clicked() {
                answer = Some(Answer::Option(0));
            }
            let other = Button::secondary(CHANGE)
                .size(Size::Large)
                .enabled(!accepting)
                .show(ui);
            if other.clicked() {
                *change = Some(String::new());
                ui.data_mut(|data| data.insert_temp(scroll_id(), true));
            }
            if skip {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = Button::ghost("Skip the interview")
                        .loading(skipping)
                        .enabled(!accepting);
                    if button.show(ui).clicked() {
                        choice = Some(Choice::Skip);
                    }
                });
            }
        });
    }
    if let Some(answer) = answer {
        outbox.push(Command::AnswerQuestion {
            conversation: id.clone(),
            question: question.id.clone(),
            answer,
        });
    }
    choice
}

#[cfg(test)]
mod tests;
